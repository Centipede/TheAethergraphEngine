# Codex Screen

**Status December 17th 2026: Coding begun**

The central job in the Codex section is to maintain the structure tree of the book.


## Functionality

This screen provides several modes meant to work with sections and subsections, which span the
entire book.

## UI

Uses the same workspace setup as the other screens: the left and right sidebars and the top header
are identical. It is not a Page Workspace, though — unlike the sub-pages in Folios, this is a
workspace for structure.


### Mode: Edit (sections)

- Add new sections
- Edit existing sections
- Delete existing sections

Sections are added by selecting headings in the section:headings viewer on the left.

The main area is split. Its left half is a table of section properties, one row per section (see
*Naming*); clicking a row opens a property editor in the right half. The table carries a code
column, and a flow row leaves it empty — a default flow has no number_code, so the blank column is
itself the sign that a node is a logical container rather than a numbered one.

The table carries an **Anchor** column — `page · block_id` of the heading a section was made
from — and the property editor repeats it beside the derived paths. Without it nothing on the
screen says which headline ended up under which parent, which is the one thing the operator is
checking while they build a tree.

#### Tool: Organise headings

Files a batch of picked headings under the sections they belong to, by where they sit in the
book. Picking the parent by hand for four hundred headings is not work anybody finishes, so this
is what makes the screen usable on a real book.

The rule is the one a reader applies without thinking: a heading belongs to the last heading
*above* it that stands at a shallower level. Reading order comes from `Page::index` and from the
per-page document order of `StructureDb::headlines`, so no page has to be parsed to work it out.
Three things follow:

- Books skip levels as they please — a stray H3 on page 3, a Part on page 10, an H3 under it.
  Nothing is refused for that: a heading with no shallower heading above it lands at the root and
  is reported. Inserting the tiers print left out is a separate job.
- The batch nests into itself, so a Part and the headings following it are placed in one press.
- A heading is **inserted among its siblings in reading order**, not appended, because
  `number_sections` renders a code from a section's position among its siblings.

Under a parent organised into flows a section cannot hang directly, so the heading goes into the
track its own carea is assigned to; a heading with no flow goes into the default track. A track
the parent does not carry is reported rather than created — flow names are the project's, and
*Add flows* is where tracks come from.

**Preview placement** runs the same pass against a copy and writes nothing, since bulk nesting has
no undo. Headings that are already sections are left alone and reported; nothing here moves a
section that is already in the tree.

#### Tool: Add flows

Reorganises a set of sections to hold parallel tracks, and the most important tool on this screen.
The user selects sections — in the section outliner or the main table, for instance all ten
top-level chapters at once — picks from a list of flow names, and presses **Add to sections**.
**Remove from sections** undoes it. Flow names come from the project overview and must match it;
there is no free text here.

Two consequences follow from the invariants in [AetherGraph.md](AetherGraph.md), and the tool has to
handle both rather than leaving the operator to repair them:

- The parent gains `subsection_principle = flows` and **must** name a `subsection_default_flow`.
  Since the default is obligatory, the tool assigns it instead of saving an invalid parent. This
  needs the project overview to mark one of its flow names as the default — *main*, by convention,
  but a name like *body* must work just as well.
- Any sections the parent already held **move down into that default flow**. This is the reparenting
  that rewrites path_full for every descendant while leaving every path_coded untouched, which is
  exactly why it belongs here and not after export.

### Mode: Compile

Compiling is the process of converting all the blocks in a section to consolidated text.

This means that blocks marked as continuing must be joined to paragraph blocks in the logical structure.

Left side of the UI is like in Edit a tree view of the structure.
Right side is the compiled / rendered version, including images etc.

Tools available are simply a Compile button and a set of checkboxes for which of the formats the selected sections should build: json (for viewing), markdown and html.

#### As built

**Status December 27th 2026.** The screen exists, and one format compiles: Markdown, from
a single button. The checkboxes the spec asks for come with the other two formats; a row
with one box in it would be furniture.

The left half is the section table from Edit mode, with the code and the coded path giving
way to a **Content** column — `14 blocks · pp. 11–12` per section, or *no content* where
the mapping holds nothing. That is this screen's one question of the tree: which rows have
something to read.

The right half renders the section the row points at, straight from
`sections/mappings/<path_full>.json` and the pages it names. Each logical block is one
paragraph, joined across the page turn where the pages say it continues, with its
`page · block_id` runs kept above it: a bridge that joined the wrong pair or a heading that
swallowed the section below it reads as prose here rather than hiding in a list of block
ids. An image block shows a placeholder until the compiler crops it, and a block the page
no longer holds is marked rather than passed over — that means the mapping is behind its
pages.

**Compiling** writes `sections/compilations/<path_full>/section.md` and the pictures it
cites under `images/` beside it, and the pane shows what it wrote until the operator asks
for the reading back. The folder is rebuilt rather than added to: everything in it is
derived, so a picture that is no longer part of the section should not survive in it. The
file stays in the project — no download — because the project folder is where the next
pass over it will look.

Two things the Markdown settles that the reading does not:

*Heading levels are the book's own.* One book is Part/Chapter/Section, the next is
Chapter/Section/Subsection, a third has nothing but Chapter. A fixed table from kind to
`#` would push a whole book down a rung for want of a Part it never had, so the book is
scanned for the heading kinds it actually uses and those are laid onto `#`, `##`, `###` in
order. The scan goes through the facts cache, one read for the book.

*Lines are joined.* A logical block is flattened to one array of lines — every line of
every hOCR block that carries it, page turn and all — and the join runs down that array,
so a word the typesetter broke across a line end comes back whole. Which hOCR block a line
sat in is a layout fact with no say in the prose. See *The line question* below.

Served by `GET /sections/mappings`, `GET /sections/mappings/<path_full>` and
`POST /sections/compilations/<path_full>`, over `routes/projects/section_compile.rs`.
Still to come: json and html, and the Compile button compiling more than one section.

#### The line question

Lines carry no hints. Blocks do — the tests and the two verdicts Bridge mode writes — but
whether one line runs on into the next is a question nobody has asked the operator yet,
and there is nowhere in the UI to answer it. The planners want it explicit in the hOCR,
the way a paragraph's edges already are.

Until then `section_compile::lines::does_line_continue` guesses, and it is the only place
in the codebase that answers the question: a trailing hyphen means the word is broken,
anything else means a space. All three hyphens glue — ASCII, unicode and soft — and a test
asserts each, since which of them Tesseract emits is a thing we have never checked.

It is wrong about a compound that falls at the line end: `Kiev-` over `Rusland` becomes
`KievRusland`. That case is asserted as currently wrong, so the day lines carry hints the
test says what changed. A third verdict, `Broken`, is in the enum for verse and addresses
and is never produced by a guess.

### Validation

The editor is where the structure invariants are kept, since it is the only place a tree gets
reshaped by hand. None of these may be saved:

- a section with no number_code, or one that collides with a sibling's
- a parent organised into flows that names no default flow
- a non-default flow with no number_code
- two sections that compose the same path_coded

The last one needs care: it does not follow from sibling-uniqueness, because omitting a tier
collapses sections that were never siblings into one coded path. It has to be checked on the
composed path, after omissions are applied — see *What the guarantees buy* in
[AetherGraph.md](AetherGraph.md).

Codes come from the level scheme rather than from typing, so in practice the editor's job is to
report what a sweep could not settle, not to police every keystroke.


## Naming

Assigning a section its names is the Codex's work. The full set and the reasoning behind it live in
[AetherGraph.md](AetherGraph.md); what this screen edits, for "Chapter IV — The Mongol Invasion", is:

| Field | How it is edited | Example |
|---|---|---|
| **path_id** | required, unique among its siblings | `ch4` |
| **number_code** | required, unique among its siblings; composed from the level scheme. A default flow is the one node that carries none | `IV` |
| **title** | the headline as the book prints it | `Chapter IV - The Mongol Invasion` |
| **pure_title** | optional: the name alone, absent where a book numbers a section without naming it | `The Mongol Invasion` |
| **title_prefix** | optional: the designation, composed and stored only on exception | `Chapter IV` |

**path_full** (`ch4.main.sec2`) and **path_coded** (`4.2`) are not edited here. Both are derived by
walking the tree, so the Codex shows them read-only: they change when a section is reparented or
renumbered, never by being typed into.

Most of these follow the project's level scheme rather than being invented per section, so the Codex
offers the composed value as the default — and has to record which fields the user has overridden,
since an edited title_prefix must survive a later change to that level's title_word.



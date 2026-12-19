# Codex Screen

**Status December 17th 2026: Coding begun**

The central job in the Codex section is to maintain the structure tree of the book.


## Functionality

This screen provides several modes meant to work with sections and subsections, which span the
entire book.

### Mode: Edit (sections)

- Add new sections
- Edit existing sections
- Delete existing sections

Sections are added by selecting headings in the section:headings viewer on the left.

The main area is split. Its left half is a table of section properties, one row per section (see
*Naming*); clicking a row opens a property editor in the right half. The table carries a code
column, and a flow row leaves it empty — a default flow has no number_code, so the blank column is
itself the sign that a node is a logical container rather than a numbered one.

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


## UI

Uses the same workspace setup as the other screens: the left and right sidebars and the top header
are identical. It is not a Page Workspace, though — unlike the sub-pages in Folios, this is a
workspace for structure.
